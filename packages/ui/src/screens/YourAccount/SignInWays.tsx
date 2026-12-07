import type { ReactNode } from 'react'

import { Brand } from '../../foundations/brands/brands'
import { Icon } from '../../foundations/Icon/Icon'
import { BrandMark } from '../../foundations/Marks/Marks'
import { Button } from '../../primitives/Button/Button'
import { IconButton } from '../../primitives/IconButton/IconButton'
import { Menu, MenuItem } from '../../primitives/Menu/Menu'
import { Problem } from '../../primitives/Problem/Problem'
import { Skeleton } from '../../primitives/Skeleton/Skeleton'
import { SettingGroup, SettingList, SettingRow } from '../../setup/Preferences/Preferences'
import s from './YourAccount.module.css'
import { type YourAccountText, yourAccountText } from './yourAccountText'

/** A way into the account, as a row: a code by email, a passkey, or an account elsewhere. */
export interface SignInWay {
  /** The passkey's id, or the account elsewhere's name (github); `email` for the code by email. */
  id: string
  kind: 'email' | 'passkey' | 'github' | 'google' | 'apple'
  title: string
  note?: string | undefined
}

/* Google's and Apple's marks, in the ink around them as the kit draws every product's (Simple Icons, CC0). */
const GOOGLE =
  'M12.48 10.92v3.28h7.84c-.24 1.84-.853 3.187-1.787 4.133-1.147 1.147-2.933 2.4-6.053 2.4-4.827 0-8.6-3.893-8.6-8.72s3.773-8.72 8.6-8.72c2.6 0 4.507 1.027 5.907 2.347l2.307-2.307C18.747 1.44 16.133 0 12.48 0 5.867 0 .307 5.387.307 12s5.56 12 12.173 12c3.573 0 6.267-1.173 8.373-3.36 2.16-2.16 2.84-5.213 2.84-7.667 0-.76-.053-1.467-.173-2.053H12.48z'
const APPLE =
  'M12.152 6.896c-.948 0-2.415-1.078-3.96-1.04-2.04.027-3.91 1.183-4.961 3.014-2.117 3.675-.546 9.103 1.519 12.09 1.013 1.454 2.208 3.09 3.792 3.039 1.52-.065 2.09-.987 3.935-.987 1.831 0 2.35.987 3.96.948 1.637-.026 2.676-1.48 3.676-2.948 1.156-1.688 1.636-3.325 1.662-3.415-.039-.013-3.182-1.221-3.22-4.857-.026-3.04 2.48-4.494 2.597-4.559-1.429-2.09-3.623-2.324-4.39-2.376-2-.156-3.675 1.09-4.61 1.09zM15.53 3.83c.843-1.012 1.4-2.427 1.245-3.83-1.207.052-2.662.805-3.532 1.818-.78.896-1.454 2.338-1.273 3.714 1.338.104 2.715-.688 3.559-1.701'

/** An account elsewhere's mark: GitHub's from the kit's brands, Google's and Apple's drawn in the ink around them. */
function ProviderMark({ kind }: { kind: 'github' | 'google' | 'apple' }) {
  if (kind === 'github') return <BrandMark brand={Brand.GitHub} size={17} />
  return (
    <svg viewBox="0 0 24 24" width={16} height={16} fill="currentColor" aria-hidden="true" focusable="false" className={s.providerMark}>
      <path d={kind === 'google' ? GOOGLE : APPLE} />
    </svg>
  )
}

const pictureOf = (way: SignInWay) =>
  way.kind === 'email' || way.kind === 'passkey'
    ? { glyph: <Icon name={way.kind === 'email' ? 'mail' : 'key'} size={14} /> }
    : { mark: <ProviderMark kind={way.kind} /> }

export interface SignInWaysProps {
  /** The ways in; undefined while they are read. */
  ways: ReadonlyArray<SignInWay> | undefined
  /** Why they couldn't be read, with a way to read them again. */
  failed?: string | undefined
  onRetry?: () => void
  /** Under the list: what didn't take, or what waits on the person. */
  notice?: ReactNode
  /** Removes a passkey, or unlinks an account elsewhere. A code by email always stays, so there is always a way in. */
  onRemove: (way: SignInWay) => void
  /** Opens the page in the browser where a passkey is added. */
  onAddPasskey: () => void
  text?: Partial<YourAccountText>
}

/** The ways into the account, each a row, with Add a passkey at the group's head; each but the email's removed from its menu. */
export function SignInWays({ ways, failed, onRetry, notice, onRemove, onAddPasskey, text }: SignInWaysProps) {
  const t = { ...yourAccountText, ...text }
  return (
    <SettingGroup
      title={t.ways}
      action={
        <Button size="small" icon="external" onClick={onAddPasskey}>
          {t.addPasskey}
        </Button>
      }
    >
      {failed !== undefined ? (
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
      ) : (
        <SettingList aria-busy={ways === undefined || undefined}>
          {ways === undefined ? (
            <Skeleton className={s.rowHolding} />
          ) : (
            ways.map((way) => (
              <SettingRow key={`${way.kind}:${way.id}`} title={way.title} note={way.note} {...pictureOf(way)} className={s.withMore}>
                {() =>
                  way.kind === 'email' ? null : (
                    <Menu
                      label={way.title}
                      align="end"
                      trigger={<IconButton icon="more" label={t.more(way.title)} size="small" className={s.more} />}
                    >
                      <MenuItem tone="danger" quiet onSelect={() => onRemove(way)}>
                        {way.kind === 'passkey' ? t.remove : t.unlink}
                      </MenuItem>
                    </Menu>
                  )
                }
              </SettingRow>
            ))
          )}
        </SettingList>
      )}
      {notice}
    </SettingGroup>
  )
}
