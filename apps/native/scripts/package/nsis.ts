import { createRequire } from 'node:module'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'

/** What electron-builder makes Windows' installer by: for the person alone, asking nothing (package.ts, and cutShort.ts, which tries it). */
export const nsisOf = (name: string) => ({
  oneClick: true,
  perMachine: false,
  allowElevation: false,
  // Electron's updater has it ask for an administrator, which nothing here does; and it is put in after the app was weighed (inPlace.nsh).
  packElevateHelper: false,
  createStartMenuShortcut: true,
  shortcutName: name,
  artifactName: '${productName}-${version}-x64-setup.${ext}',
  include: join(import.meta.dirname, 'installer.nsh'),
})

/** electron-builder, which is apps/desktop's. */
export const electronBuilder = async () => {
  const desktop = join(import.meta.dirname, '..', '..', '..', 'desktop', 'package.json')
  const { build } = (await import(pathToFileURL(createRequire(desktop).resolve('electron-builder')).href)) as {
    readonly build: (options: Readonly<Record<string, unknown>>) => Promise<unknown>
  }
  return build
}
