/*
 * The page that shows a file in the native app (crates/web/src/canvases/viewer.rs): the desktop's own viewer, whole, in
 * the web content helper, which reads PDF, Office files, notebooks, tables, films and sounds as it does in the window.
 * The page is served by the app with the file beside it, and its policy lets it fetch nothing else. Its address says the
 * file's name, the app's language and its theme; the theme changes under it by `altharTheme`.
 */

// The language first: what the kit reads as its modules load is in it.
import './language'

import '@fontsource-variable/inter'
import '@fontsource-variable/jetbrains-mono'
import '@althar/ui/styles.css'
import './viewer.css'

import { createElement } from 'react'
import { createRoot } from 'react-dom/client'

import { FileViewer } from '@althar/ui/files'

const asked = new URLSearchParams(location.search)

/** Light or dark, as the window is. */
const theme = (name: string) => {
  document.documentElement.dataset['theme'] = name === 'dark' ? 'dark' : 'light'
}
theme(asked.get('theme') ?? 'light')
Object.assign(globalThis, { altharTheme: theme })

const root = document.getElementById('root')
if (root === null) throw new Error('The page has nowhere to show a file.')
createRoot(root).render(
  createElement(FileViewer, {
    file: { name: asked.get('name') ?? '', url: new URL('.file', location.href).href, version: asked.get('version') ?? '' },
    // The app hands a web address to the person's browser, and goes nowhere itself.
    onLink: (url: string) => void window.open(url),
  }),
)
