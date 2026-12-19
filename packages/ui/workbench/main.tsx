import '@fontsource-variable/inter'
import '@fontsource-variable/jetbrains-mono'
import '../src/styles/global.css'

import { createRoot } from 'react-dom/client'

import { Workbench } from './Workbench'

/*
 * A prototype, not the app: three ways for a workspace to open inside the window
 * rather than in one of its own, drawn from the kit's real components and
 * screens on the demo projects. The bar at the foot swaps them in place.
 * Delete this folder once a direction is picked to build (DESIGN.md).
 */

const root = document.getElementById('root')
if (root !== null) createRoot(root).render(<Workbench />)
