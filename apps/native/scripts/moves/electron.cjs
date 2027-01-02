// The shipped Electron, sealing and opening as Althar's does (apps/desktop/src/main/system/sealing.ts): given its data folder
// and a JSON list of asks, `{ seal }` or `{ open }`, it prints a line for each. Run by sealing.ts.
const { app, safeStorage } = require('electron')

const [folder, asks] = process.argv.slice(-2)
app.setName('Althar')
app.setPath('userData', folder)
if (process.platform === 'linux') app.commandLine.appendSwitch('password-store', 'gnome-libsecret')
app.on('window-all-closed', () => undefined)
void app.whenReady().then(() => {
  const answers = JSON.parse(asks).map((ask) => {
    try {
      return ask.seal === undefined
        ? { opened: safeStorage.decryptString(Buffer.from(ask.open, 'base64')) }
        : { sealed: safeStorage.encryptString(ask.seal).toString('base64') }
    } catch (error) {
      return { failed: String(error) }
    }
  })
  process.stdout.write(`\nANSWERS ${JSON.stringify(answers)}\n`)
  // Quit rather than ended, so what it keeps (Windows' `Local State`) is written.
  app.quit()
})
