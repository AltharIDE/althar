import { chmodSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { describe, expect, it } from 'vitest'

import { putsInOneStep } from '../../../src/main/updates/appImage'

/** What electron-updater holds: what came down, and the names it said the app has since. */
const updater = (brought: string | null) => {
  const names: Array<string> = []
  return {
    names,
    installerPath: brought,
    doInstall: (_: { isForceRunAfter: boolean }): boolean => {
      throw new Error('electron-updater’s own')
    },
    emit: (_: string, path: string) => names.push(path),
  }
}

// An AppImage is Linux's, and run to install.
describe.skipIf(process.platform === 'win32')('an AppImage’s update', () => {
  const folders = () => {
    const home = mkdtempSync(join(tmpdir(), 'althar-appimage-'))
    mkdirSync(join(home, 'Apps'))
    const brought = join(home, 'Althar-0.14.0.AppImage')
    writeFileSync(brought, `#!/bin/sh\necho "$APPIMAGE_EXIT_AFTER_INSTALL" > '${join(home, 'ran')}'\n`)
    chmodSync(brought, 0o755)
    return { home, apps: join(home, 'Apps'), brought }
  }

  it('takes the place of the one that runs, and is run to install', () => {
    const { home, apps, brought } = folders()
    const running = join(apps, 'Althar.AppImage')
    writeFileSync(running, 'old')
    const held = updater(brought)
    putsInOneStep(held, running)
    expect(held.doInstall({ isForceRunAfter: false })).toBe(true)
    expect(readFileSync(running, 'utf8')).toContain('#!/bin/sh')
    expect(readFileSync(join(home, 'ran'), 'utf8').trim()).toBe('true')
    expect(readdirSync(apps)).toEqual(['Althar.AppImage'])
    expect(held.names).toEqual([])
  })

  it('goes by its own version where the one that runs did, which goes', () => {
    const { apps, brought } = folders()
    const running = join(apps, 'Althar-0.13.0.AppImage')
    writeFileSync(running, 'old')
    const held = updater(brought)
    putsInOneStep(held, running)
    held.doInstall({ isForceRunAfter: false })
    expect(readdirSync(apps)).toEqual(['Althar-0.14.0.AppImage'])
    expect(held.names).toEqual([join(apps, 'Althar-0.14.0.AppImage')])
  })

  it('leaves the one that runs where the new one can’t come', () => {
    const { home, apps } = folders()
    const running = join(apps, 'Althar.AppImage')
    writeFileSync(running, 'old')
    const held = updater(join(home, 'never-came.AppImage'))
    putsInOneStep(held, running)
    expect(() => held.doInstall({ isForceRunAfter: false })).toThrow(/ENOENT/)
    expect(readFileSync(running, 'utf8')).toBe('old')
    expect(existsSync(join(apps, '.Althar.AppImage.new'))).toBe(false)
    const none = updater(null)
    putsInOneStep(none, running)
    expect(() => none.doInstall({ isForceRunAfter: false })).toThrow('Nothing came down')
  })
})
