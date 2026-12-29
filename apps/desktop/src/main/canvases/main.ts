import { readFileSync } from 'node:fs'
import { join } from 'node:path'

import { words } from '@althar/words'
import { shell, type WebContents } from 'electron'

import { outsideOf } from '../browser/addresses'
import { tell } from '../ipc/ipc'
import { downloadBoard, downloadCanvas } from './download'
import { handleCanvases } from './ipc'
import { canvasTokens } from './tokens'
import { type Canvases, startCanvases } from './views'

/*
 * The HTML canvases beside the conversations, as main holds them once the
 * app is ready (ADR-104): each in its project's canvas partition, drawn from
 * the artifact store the runtime keeps in the profile, a canvas of boards on
 * Althar's own ground; reaching none of the ports Althar's runtime listens
 * on; and answering only Althar's own windows on this computer's workspace.
 */

export interface CanvasesHere {
  /** The folder main runs from in the build, which the ground's and the chip's scripts are found from. */
  readonly here: string
  readonly profile: string
  /** The ports Althar's runtime listens on, as it says once it is ready. */
  readonly listening: () => ReadonlySet<number>
  /** Whether web contents are one of Althar's own windows on this computer's workspace. */
  readonly mineLocal: (contents: WebContents) => boolean
}

export const showCanvases = ({ here, profile, listening, mineLocal }: CanvasesHere) => {
  // The ground a canvas of boards is drawn on, read once it is first wanted.
  let groundScript: string | null = null
  let chipScript: string | null = null
  const artifacts = join(profile, 'artifacts')
  let canvases: Canvases | undefined
  canvases = startCanvases({
    root: artifacts,
    tokens: () => canvasTokens(),
    ground: () => (groundScript ??= readFileSync(join(here, '../overlay/ground.js'), 'utf8')),
    chip: () => (chipScript ??= readFileSync(join(here, '../overlay/chip.js'), 'utf8')),
    stills: join(profile, 'canvas-stills'),
    tell: (window, key, news) => {
      if (!window.isDestroyed()) tell(window.webContents, 'althar:canvas-ground', key, news)
    },
    listening,
    outside: (address) => {
      const out = outsideOf(address)
      if (out !== null) void shell.openExternal(out)
    },
    // Drawn with the views' own sessions, once they're made.
    download: (window, request) =>
      canvases === undefined
        ? Promise.resolve({ kind: 'failed', why: words.main.app.canvases.boardFailed })
        : downloadBoard(artifacts, canvases)(window, request),
  })
  handleCanvases(canvases, mineLocal, downloadCanvas(artifacts, canvases))
  return canvases
}
