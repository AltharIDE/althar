import { type ComponentType, type ReactNode, useId } from 'react'

import type { HeadingLevel } from '@althar/ui/primitives'

import { useLook } from '../state.ts'
import { cut, Page, Row, Rows, Section } from './Page'

/*
 * The kit's settings parts, as the system draws them while a look is picked (the seams in vite.config.ts): the page
 * every section is on (SettingsLayout) as a Page; SettingGroup as a Section, its note under its ⓘ; SettingList as Rows;
 * SettingRow (and SettingSwitch, made of it) as a Row, its glyph gone, its note cut to one short line with the rest
 * under its ⓘ. So every settings page built from them takes the system: Althar's own and each project's.
 */

type Today<P> = ComponentType<P>

interface LayoutProps {
  readonly side: ReactNode
  readonly banner?: ReactNode
  readonly section: string
  readonly title: string
  readonly lede?: string
  readonly children: ReactNode
  readonly headingLevel?: HeadingLevel
  readonly className?: string
}

export function LabSettingsLayout({ props, Today }: { readonly props: LayoutProps; readonly Today: Today<LayoutProps> }) {
  const look = useLook()
  if (look === 'today') return <Today {...props} />
  return (
    <Page
      title={props.title}
      side={props.side}
      section={props.section}
      {...(props.lede === undefined ? {} : { tip: props.lede })}
      {...(props.banner === undefined ? {} : { banner: props.banner })}
      {...(props.headingLevel === undefined ? {} : { headingLevel: props.headingLevel })}
      {...(props.className === undefined ? {} : { className: props.className })}
    >
      {props.children}
    </Page>
  )
}

interface GroupProps {
  readonly title: string
  readonly note?: ReactNode
  readonly action?: ReactNode
  readonly headingLevel?: HeadingLevel
  readonly children: ReactNode
  readonly className?: string
}

export function LabSettingGroup({ props, Today }: { readonly props: GroupProps; readonly Today: Today<GroupProps> }) {
  const look = useLook()
  if (look === 'today') return <Today {...props} />
  return (
    <Section
      title={props.title}
      {...(props.note === undefined ? {} : { tip: props.note })}
      {...(props.action === undefined ? {} : { action: props.action })}
      {...(props.headingLevel === undefined ? {} : { headingLevel: props.headingLevel })}
    >
      {props.children}
    </Section>
  )
}

interface ListProps {
  readonly children: ReactNode
  readonly className?: string
}

export function LabSettingList({ props, Today }: { readonly props: ListProps; readonly Today: Today<ListProps> }) {
  const look = useLook()
  if (look === 'today') return <Today {...props} />
  return <Rows>{props.children}</Rows>
}

interface RowProps {
  readonly title: string
  readonly note?: ReactNode
  readonly glyph?: ReactNode
  readonly mark?: ReactNode
  readonly indent?: boolean | undefined
  readonly children: (ids: { labelledBy: string; describedBy?: string }) => ReactNode
  readonly under?: ReactNode
  readonly className?: string
}

export function LabSettingRow({ props, Today }: { readonly props: RowProps; readonly Today: Today<RowProps> }) {
  const look = useLook()
  const id = useId()
  if (look === 'today') return <Today {...props} />
  const { line, tip } = cut(props.note)
  const ids = { labelledBy: `${id}-t`, ...(line == null ? {} : { describedBy: `${id}-n` }) }
  return (
    <Row
      name={props.title}
      line={line}
      tip={tip}
      {...(props.mark === undefined ? {} : { mark: props.mark })}
      control={props.children(ids)}
      {...(props.under === undefined ? {} : { under: props.under })}
      indent={props.indent === true}
      ids={ids}
    />
  )
}
