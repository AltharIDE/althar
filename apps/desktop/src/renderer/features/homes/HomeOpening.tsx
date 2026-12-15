import { TitleBar } from '@althar/ui/chrome'
import { Icon } from '@althar/ui/foundations'
import { Button, Problem } from '@althar/ui/primitives'
import { words } from '@althar/words'

import type { HomesHost, RemoteHome } from '../../../homes/homes'
import type { Host } from '../../data/Services'
import { useHostChrome } from '../../shared/window/useWindowChrome'
import { Chip } from './HomeConnections'
import { Working } from './ConnectHome'
import s from './Homes.module.css'

const text = words.app.connections.homeOpening

/*
 * A home's window before it first connects: the home's name and host, and
 * how it is going; where it couldn't connect, why, with Try again, or Go back
 * to the window it took the place of (closing it where it opened apart). The
 * home leads its bar, as it does once the window is open.
 */
export function HomeOpening({ host, homes, home, problem }: { host: Host; homes: HomesHost; home: RemoteHome; problem: string | null }) {
  const chrome = useHostChrome(host)
  return (
    <div className={s.opening}>
      <TitleBar {...chrome} end={<Chip homes={homes} />}>
        <Chip homes={homes} place="start" />
      </TitleBar>
      <main className={s.openingBody}>
        <Icon name={problem === null ? 'home' : 'unlinked'} size={28} className={s.openingGlyph} />
        <h1 className={s.openingName}>{home.name}</h1>
        <span className={s.target}>{home.ssh?.target ?? home.https?.origin ?? ''}</span>
        <div className={s.openingState}>
          {problem === null ? (
            <Working>{home.https === undefined ? text.overSsh : text.securely}</Working>
          ) : (
            <>
              <Problem size="small">{problem}</Problem>
              <span className={s.openingActions}>
                <Button onClick={() => host.window('back')}>{text.goBack}</Button>
                <Button variant="signal" onClick={() => void homes.reconnect().catch(() => undefined)}>
                  {text.tryAgain}
                </Button>
              </span>
            </>
          )}
        </div>
      </main>
    </div>
  )
}
