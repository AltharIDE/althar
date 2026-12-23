// The shipped Electron, telling Windows to open it at login or not, as Althar's does (apps/desktop's main/diagnostics/launch.ts
// and preferences/loginItem.ts). Run by login.ts.
const { app } = require('electron')

app.setName('Althar')
void app.whenReady().then(() => {
  app.setLoginItemSettings({ openAtLogin: process.argv.at(-1) === 'true', args: ['--hidden'] })
  app.quit()
})
