/*
 * A PC with Windows, said before anything of the app's is loaded: the kit reads the system once, as its modules load
 * (foundations/device.ts, keys.ts), so This PC and Ctrl are said where a Mac's words would be. main.tsx puts the whole
 * host in its place.
 */
Object.defineProperty(window, 'althar', { value: { platform: 'win32' }, configurable: true, writable: true })

/*
 * Where the lab is shown in a sandboxed frame (a shared copy of its build), the browser may refuse storage. The app and
 * the lab keep small things there (tabs, drafts, the lab's choices), so a frame with none gets one in memory instead,
 * lost on reload, rather than a blank page.
 */
const kept = (): boolean => {
  try {
    window.localStorage.setItem('wsl-lab:probe', '1')
    window.localStorage.removeItem('wsl-lab:probe')
    return true
  } catch {
    return false
  }
}
if (!kept()) {
  const all = new Map<string, string>()
  const memory: Storage = {
    get length() {
      return all.size
    },
    clear: () => all.clear(),
    getItem: (key) => all.get(key) ?? null,
    key: (index) => [...all.keys()][index] ?? null,
    removeItem: (key) => void all.delete(key),
    setItem: (key, value) => void all.set(key, String(value)),
  }
  Object.defineProperty(window, 'localStorage', { value: memory, configurable: true })
  Object.defineProperty(window, 'sessionStorage', { value: memory, configurable: true })
}
