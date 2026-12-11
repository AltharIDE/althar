import { Nav } from '../../../shared/Nav'
import { Command } from './Command'
import { Dock } from './Dock'
import l from './LabNav.module.css'
import { Rail } from './Rail'
import { Tabs } from './Tabs'

/*
 * PROTOTYPE (heroLab): the lab's navs that aren't the lens's row (Nav's
 * morph): the app's rail down the left, the app's bar of tabs across the
 * top, one field for the whole site, a dock over the window's foot. Short of
 * a laptop's width, the rail, the tabs and the field give way to the lens and
 * its Menu, as the site has it; the dock stays, as an app's tabs.
 */

export type LabLook = 'rail' | 'tabs' | 'command' | 'dock'

export function LabNav({ look }: { look: LabLook }) {
  if (look === 'dock') return <Dock />
  return (
    <>
      <div className={l.wide}>{look === 'rail' ? <Rail /> : look === 'tabs' ? <Tabs /> : <Command />}</div>
      <div className={l.narrow}>
        <Nav />
      </div>
    </>
  )
}
