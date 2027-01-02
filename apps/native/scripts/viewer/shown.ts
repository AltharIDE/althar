/*
 * The page that shows a file in the native app (crates/web/src/canvases/viewer.rs): the desktop's own viewer, whole, in
 * the web content helper, which reads PDF, Office files, notebooks, tables, films and sounds as it does in the window.
 * The page is served by the app with the file beside it, and its policy lets it fetch nothing else. Its address says the
 * file's name, the app's language and its theme; the theme changes under it by `altharTheme`, and the
 * window's find key, where the focus is in what holds the page, comes by `altharFind`.
 */

import '@fontsource-variable/inter'
import '@fontsource-variable/jetbrains-mono'
import '@althar/ui/styles.css'
import './viewer.css'

import { createElement } from 'react'
import { createRoot } from 'react-dom/client'

import { FileViewer } from '@althar/ui/files'
import { isMac, primaryDown } from '@althar/ui/foundations'

const asked = new URLSearchParams(location.search)

/** Light or dark, as the window is. */
const theme = (name: string) => {
  document.documentElement.dataset['theme'] = name === 'dark' ? 'dark' : 'light'
}
theme(asked.get('theme') ?? 'light')

/**
 * Find, asked for with the focus in what holds the file: in the window, round this page, or on the page itself, which no
 * press left on anything. The viewer hears its key on its own part, as it does in the desktop's window.
 */
const find = () => {
  const key = new KeyboardEvent('keydown', { key: 'f', metaKey: isMac, ctrlKey: !isMac, bubbles: true, cancelable: true })
  document.querySelector('[data-file-viewer]')?.dispatchEvent(key)
}
document.addEventListener('keydown', (event) => {
  if (event.target !== document.body || event.key.toLowerCase() !== 'f' || !primaryDown(event) || event.shiftKey || event.altKey) return
  event.preventDefault()
  find()
})
Object.assign(globalThis, { altharTheme: theme, altharFind: find })

const root = document.getElementById('root')
if (root === null) throw new Error('The page has nowhere to show a file.')
createRoot(root).render(
  createElement(FileViewer, {
    file: { name: asked.get('name') ?? '', url: new URL('.file', location.href).href, version: asked.get('version') ?? '' },
    // The app hands a web address to the person's browser, and goes nowhere itself; what a file says opens nothing else.
    onLink: (url: string) => {
      if (/^https?:/i.test(url)) window.open(url)
    },
    // Where the file's kind has an app here, one that can't be shown is offered in it: the app hears this address.
    ...(asked.has('app') ? { onOpen: () => void window.open(new URL('.app', location.href).href) } : {}),
  }),
)
