import type { ReactNode } from 'react'

import { Icon } from '../../foundations/Icon/Icon'
import { Button } from '../../primitives/Button/Button'
import { IconButton } from '../../primitives/IconButton/IconButton'
import { Menu, MenuItem } from '../../primitives/Menu/Menu'
import { Problem } from '../../primitives/Problem/Problem'
import { Skeleton } from '../../primitives/Skeleton/Skeleton'
import { SettingGroup, SettingList, SettingRow } from '../../setup/Preferences/Preferences'
import s from './YourAccount.module.css'
import { type YourAccountText, yourAccountText } from './yourAccountText'

/** Where the person is signed in, as a row: here, another of their computers (or a phone, or a server), or a browser. */
export interface SignedInPlace {
  id: string
  kind: 'here' | 'app' | 'browser'
  title: string
  note?: string
}

const GLYPH = { here: 'computer', app: 'worker', browser: 'globe' } as const

export interface SignedInPlacesProps {
  /** Here first; undefined while they are read. */
  places: ReadonlyArray<SignedInPlace> | undefined
  failed?: string | undefined
  onRetry?: () => void
  /** Under the list: what didn't take, or what waits on the person. */
  notice?: ReactNode
  /** Signs this computer out. */
  onSignOutHere: () => void
  /** Signs another place out. */
  onSignOut: (place: SignedInPlace) => void
  text?: Partial<YourAccountText>
}

/**
 * Where the person is signed in: this computer first, with Sign out at its end; then their other computers and
 * browsers, each signed out from its menu. Its projects stay on it and keep working. This computer's row is there
 * whatever the cloud says, or while it can't be asked, so signing out of it never waits on the cloud.
 */
export function SignedInPlaces({ places, failed, onRetry, notice, onSignOutHere, onSignOut, text }: SignedInPlacesProps) {
  const t = { ...yourAccountText, ...text }
  const here: SignedInPlace = places?.find((place) => place.kind === 'here') ?? { id: 'here', kind: 'here', title: t.here }
  const elsewhere = places?.filter((place) => place.kind !== 'here')
  const row = (place: SignedInPlace) => (
    <SettingRow
      key={place.id}
      title={place.title}
      {...(place.note === undefined ? {} : { note: place.note })}
      glyph={<Icon name={GLYPH[place.kind]} size={14} />}
      className={s.withMore}
    >
      {() =>
        place.kind === 'here' ? (
          <Button size="small" icon="signOut" onClick={onSignOutHere}>
            {t.signOut}
          </Button>
        ) : (
          <Menu
            label={place.title}
            align="end"
            trigger={<IconButton icon="more" label={t.more(place.title)} size="small" className={s.more} />}
          >
            <MenuItem icon="signOut" tone="danger" quiet onSelect={() => onSignOut(place)}>
              {t.signOutThere}
            </MenuItem>
          </Menu>
        )
      }
    </SettingRow>
  )
  return (
    <SettingGroup title={t.places} note={t.placesNote}>
      <SettingList aria-busy={(failed === undefined && places === undefined) || undefined}>
        {row(here)}
        {failed === undefined && (elsewhere === undefined ? <Skeleton className={s.rowHolding} /> : elsewhere.map(row))}
      </SettingList>
      {failed !== undefined && (
        <Problem
          as="div"
          action={
            onRetry === undefined ? undefined : (
              <Button size="small" onClick={onRetry}>
                {t.tryAgain}
              </Button>
            )
          }
        >
          {failed}
        </Problem>
      )}
      {notice}
    </SettingGroup>
  )
}
