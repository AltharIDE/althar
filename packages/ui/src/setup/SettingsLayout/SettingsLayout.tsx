import { type ReactNode, useId } from 'react'

import { words } from '@althar/words'

import { cx } from '../../lib/dom/cx'
import { Heading, type HeadingLevel } from '../../primitives/Heading/Heading'
import { InSettingsPage } from '../SettingParts/inSettingsPage'
import { SettingInfo } from '../SettingParts/SettingInfo'
import s from './SettingsLayout.module.css'

/*
 * A page of settings, laid out alike wherever there is one (Althar's own, a project's): down the side, the way to each
 * page, a SettingsNav and what goes with it; beside it, the page open, on the canvas. A page is its title, with an ⓘ
 * for what it is for, and its sections under it, each a name and its rows on a white panel (SettingGroup,
 * SettingList, SettingRow, SettingItems, which draw the settings system here). Never a lede: hierarchy comes from four
 * sizes of type and space. The side stays in sight while a long page scrolls; on a narrow window it goes over the page.
 */

export interface SettingsLayoutProps {
  /** Down the side: the pages, and what goes above or under them. */
  side: ReactNode
  /** Across the top of the page, above both columns: what holds for all of Settings, as an account that waits to be deleted. */
  banner?: ReactNode
  /** The page open, by its id: another is a sheet of its own, so nothing half done in one carries over to the next. */
  section: string
  /** The page's name, its heading. */
  title: string
  /** What the page is for, under its title's ⓘ. */
  lede?: string
  /** What is done for the whole page, at the end of its title. */
  action?: ReactNode
  /** What is on the page. */
  children: ReactNode
  /** The title's rank: the page's own, or one under the heading of what the settings are of, such as a project's name. */
  headingLevel?: HeadingLevel
  className?: string
}

export function SettingsLayout({ side, banner, section, title, lede, action, children, headingLevel = 1, className }: SettingsLayoutProps) {
  const named = useId()
  return (
    <InSettingsPage.Provider value>
      <div className={cx(s.page, className)}>
        {banner}
        <div className={s.columns}>
          <aside className={s.side}>{side}</aside>
          <main className={s.main}>
            {/* A region named by its title, as a panel was: a page is found by its name. */}
            <section className={s.sheet} key={section} data-section={section} aria-labelledby={named}>
              <header className={s.head}>
                <Heading level={headingLevel} id={named} className={s.title}>
                  {title}
                </Heading>
                {lede !== undefined && <SettingInfo text={{ label: words.kit.setup.settingsLayout.about(title) }}>{lede}</SettingInfo>}
                {action !== undefined && <div className={s.action}>{action}</div>}
              </header>
              <div className={s.body}>{children}</div>
            </section>
          </main>
        </div>
      </div>
    </InSettingsPage.Provider>
  )
}
