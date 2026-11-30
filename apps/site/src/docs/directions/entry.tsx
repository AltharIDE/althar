import '@fontsource-variable/inter'
import '@fontsource-variable/jetbrains-mono'
import '@althar/ui/styles.css'
import '../../styles/base.css'

import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'

import { SITE } from '../../content/facts'
import { Pathname } from '../../lib/pathname'
import { Directions } from './Directions'

/*
 * The directions on their own, built to share as a static page
 * (vite.config.ts beside this): light only, as prototypes are, and the
 * site's own links sent to the live site, since only this page is here.
 */

const root = document.documentElement
const light = () => {
  if (root.dataset.theme !== 'light') root.dataset.theme = 'light'
}
light()
new MutationObserver(light).observe(root, { attributes: true, attributeFilter: ['data-theme'] })

const outward = () => {
  for (const a of document.querySelectorAll<HTMLAnchorElement>('a[href^="/"]')) {
    a.href = `${SITE}${a.getAttribute('href')}`
    a.target = '_blank'
  }
}
new MutationObserver(outward).observe(document.body, { childList: true, subtree: true })

createRoot(document.getElementById('app')!).render(
  <StrictMode>
    <Pathname value="/docs">
      <a className="skip" href="#main">
        Skip to content
      </a>
      <Directions />
    </Pathname>
  </StrictMode>,
)
