import { execFileSync, spawn } from 'node:child_process'
import { existsSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'

import { test } from '@playwright/test'

/* A look at what Electron's own Edit menu does on a Mac, taken out again once read. */

const MAIN = `const { app, BrowserWindow, Menu } = require('electron'); const fs = require('fs')
app.whenReady().then(async () => {
  Menu.setApplicationMenu(Menu.buildFromTemplate([{ role: 'appMenu' }, { role: 'editMenu' }]))
  const w = new BrowserWindow({ width: 600, height: 400 }); await w.loadURL('data:text/html,<textarea id=a autofocus style="width:500px;height:200px"></textarea>'); app.focus({ steal: true }); w.focus()
  fs.writeFileSync(process.env.OUT + '.pid', String(process.pid))
  setInterval(async () => fs.writeFileSync(process.env.OUT, JSON.stringify(await w.webContents.executeJavaScript('[a.value, document.hasFocus()]'))), 100)
})`

test('what Electron does', async () => {
  test.skip(process.platform !== 'darwin', 'A Mac’s')
  const home = mkdtempSync(join(tmpdir(), 'althar-probe-'))
  writeFileSync(join(home, 'main.js'), MAIN)
  writeFileSync(join(home, 'package.json'), '{"name":"probe","main":"main.js"}')
  const require = createRequire(import.meta.url)
  const folder = dirname(require.resolve('electron/package.json'))
  if (!existsSync(join(folder, 'path.txt'))) execFileSync('node', [join(folder, 'install.js')], { stdio: 'inherit' })
  const out = join(home, 'out')
  const electron = require('electron') as unknown as string
  const child = spawn(electron, [home], { env: { ...process.env, OUT: out }, stdio: 'inherit' })
  const wait = (ms: number) => execFileSync('sleep', [String(ms / 1000)])
  for (let at = 0; at < 100 && !existsSync(`${out}.pid`); at++) wait(200)
  const pid = readFileSync(`${out}.pid`, 'utf8')
  wait(2000)
  const says = (script: string) => {
    try {
      return execFileSync('osascript', ['-e', script], { encoding: 'utf8' }).trim()
    } catch (error) {
      return String(error).slice(0, 400)
    }
  }
  const to = (does: string) => says(`tell application "System Events" to tell (first process whose unix id is ${pid})\n${does}\nend tell`)
  const page = () => (wait(700), readFileSync(out, 'utf8'))
  const marks = () =>
    to(`set said to ""
    repeat with sub in {"Substitutions", "Speech"}
      repeat with one in menu items of menu 1 of menu item sub of menu "Edit" of menu bar 1
        set said to said & (name of one as text) & "[" & (value of attribute "AXMenuItemMarkChar" of one as text) & "|" & (enabled of one as text) & "] "
      end repeat
    end repeat
    return said`)
  const press = (menu: string, item: string) =>
    to(`click menu item "${item}" of menu 1 of menu item "${menu}" of menu "Edit" of menu bar 1`)
  const type = (words: string) => says(`tell application "System Events" to keystroke "${words}"`)
  const line = (...all: ReadonlyArray<unknown>) => console.warn('PROBE', ...all)
  line('system', says('do shell script "defaults read -g | grep -i substitution; sw_vers -productVersion; true"'))
  line('front', to('set frontmost to true'), 'items', to('return name of menu items of menu "Edit" of menu bar 1'))
  line('marks', marks())
  line('typed', type('\\"hi\\" it\'s -- ok omw '), page())
  for (const item of ['Smart Quotes', 'Smart Dashes', 'Text Replacement']) line('press', item, press('Substitutions', item))
  line('marks', marks())
  line('typed', type(' \\"hi\\" it\'s -- ok omw '), page())
  line('undo', says('tell application "System Events" to keystroke "z" using command down'), page())
  line('panel', press('Substitutions', 'Show Substitutions'), to('return name of windows'))
  line('speak', press('Speech', 'Start Speaking'), marks())
  line('stop', press('Speech', 'Stop Speaking'), marks())
  line('defaults', says('do shell script "defaults read com.github.Electron; true"'))
  child.kill()
})
