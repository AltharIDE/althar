import { useEffect, useId } from 'react'
import { useNavigate } from '@tanstack/react-router'
import { ChromeButton } from '@althar/ui/chrome'
import { chord, keys, Icon } from '@althar/ui/foundations'
import { Button, Menu, MenuGroup, MenuItem, MenuSeparator, Spinner, VisuallyHidden } from '@althar/ui/primitives'

import type { HomeState, HomesHost, HomesOverview } from '../../../homes/homes'
import type { Host } from '../../data/Services'
import { useServices } from '../../data/Services'
import { useWorkers } from '../../shared/computers/useWorkers'
import { device } from '../../shared/words/device'
import { ConnectHome } from './ConnectHome'
import { ManageHomes } from './ManageHomes'
import { PhonesDialog } from '../phones/PhonesDialog'
import { SetupChip } from './SetUp'
import { type AHome, goesElsewhere, useOtherHomes } from '../../shared/computers/otherHomes'
import { homesUi, livenessOf, openedAgo, useHomeSetup, useHomesOverview, useHomeState, useHomesUi } from './useHomes'
import { useWindowHome } from './windowHome'
import { useFeaturesOf } from '../../shared/window/features'
import s from './Homes.module.css'

/*
 * The window's home in its bar. With another home to go to, the home it's on
 * leads the bar, before its tabs: its glyph and name, a violet dot where
 * something waits on the person in another home, and a dropped connection
 * said in it with Reconnect beside it, the window staying as it was, readable.
 * Its menu, Computers, is every home with what waits there or how it stands;
 * picking one takes this window there in place, the home it was on parked
 * behind it until the person comes back (main/windows/windowPlaces.ts), and
 * picking it with ⌘, Ctrl or Shift held opens it in a window of its own.
 * With no other home yet, this computer's window has the plug at the bar's
 * end, as before, for its first. Then Connect a home…, Manage homes…; Add a
 * worker… and Manage workers…, in Settings › Computers, where the window can
 * reach it; then Pair a phone… for the window's home, where the window may
 * pair one with it.
 */

const SHORTCUT = chord(keys.mod, keys.shift, 'H')

/** The menu's name, and the chip's in this computer's window. */
const MENU = 'Computers'

const text = {
  /** Said of the home's glyph where something waits on the person in another home. */
  elsewhere: 'Something needs you in another home',
  thisWindow: 'This window',
}

/** Where the window's home goes in its bar: before the tabs, or the plug at the end. */
export type HomePlace = 'start' | 'end'

/** The home's workers, from the menu: adding one, and Settings › Computers, where they are. Where the window has none to reach, not offered. */
export interface MenuWorkers {
  readonly onAdd: () => void
  readonly onManage: () => void
  /** It has workers already, so there are some to manage. */
  readonly any: boolean
}

/**
 * How a home stands in the homes' menu, after its name: how many calls wait on the person there (a number), or else
 * how many tasks run there, that its connection dropped, or when it was last opened (words); nothing for this computer
 * with nothing going on.
 */
export const standingOf = (
  home: AHome,
  overview: HomesOverview | null,
  ago: (at: number | undefined) => string,
): number | string | null => {
  if (home.yours > 0) return home.yours
  if (home.working > 0) return `${home.working} running`
  if (home.local) return null
  const saved = overview?.homes.find((one) => one.id === home.id)
  if (saved !== undefined && livenessOf(overview, saved) === 'down') return 'Disconnected'
  return ago(overview?.opened[home.id])
}

/** What waits on the person in a home, after its name in the menu: the tabs' violet dot, and how many. */
function Yours({ n }: { n: number }) {
  return (
    <span className={s.yours}>
      <span className={s.dot} aria-hidden="true" />
      {n}
      <VisuallyHidden>{n === 1 ? ' thing needs you' : ' things need you'}</VisuallyHidden>
    </span>
  )
}

/** The menu of homes, from the chip. */
function HomesMenu({
  homes,
  here,
  overview,
  others,
  go,
  trigger,
  workers,
  phones = false,
}: {
  homes: HomesHost
  here: HomeState
  overview: HomesOverview | null
  /** Every home but this window's, this computer first. */
  others: readonly AHome[]
  go: (home: AHome, apart: boolean) => void
  trigger: React.ReactElement
  workers?: MenuWorkers | undefined
  /** Pair a phone… is offered: the window may pair one with its home. */
  phones?: boolean | undefined
}) {
  const { menu, problem } = useHomesUi()
  const saved = overview?.homes ?? []
  const remote = here.current.kind !== 'local' ? here.current.home : null
  const item = (home: AHome) => {
    const standing = standingOf(home, overview, openedAgo)
    const target = saved.find((one) => one.id === home.id)
    return (
      <MenuItem
        key={home.id}
        lead={<Icon name={home.local ? 'computer' : 'home'} />}
        {...(standing === null ? {} : { hint: typeof standing === 'number' ? <Yours n={standing} /> : standing })}
        {...(target === undefined
          ? {}
          : { description: <span className={s.target}>{target.ssh?.target ?? target.https?.origin ?? ''}</span> })}
        onSelect={(pick) => go(home, pick.apart)}
      >
        {home.name}
      </MenuItem>
    )
  }
  return (
    <Menu
      label={MENU}
      trigger={trigger}
      align={goesElsewhere(here, overview) ? 'start' : 'end'}
      width={300}
      descriptions="under"
      open={menu}
      onOpenChange={(open) => homesUi.set({ menu: open, ...(open ? {} : { problem: null }) })}
    >
      {problem !== null && (
        <>
          <p className={s.menuProblem} role="alert">
            {problem}
          </p>
          <MenuSeparator />
        </>
      )}
      {remote !== null && here.connection === 'disconnected' && (
        <>
          <MenuItem
            icon="reload"
            {...(here.problem === undefined ? {} : { description: here.problem })}
            onSelect={() => void homes.reconnect().catch(() => undefined)}
          >
            Reconnect
          </MenuItem>
          <MenuSeparator />
        </>
      )}
      <MenuGroup label="Homes">
        <MenuItem
          lead={<Icon name={remote === null ? 'computer' : 'home'} />}
          hint={text.thisWindow}
          {...(remote === null
            ? {}
            : { description: <span className={s.target}>{remote.ssh?.target ?? remote.https?.origin ?? ''}</span> })}
          onSelect={() => homesUi.set({ menu: false })}
        >
          {remote === null ? device.This : remote.name}
        </MenuItem>
        {others.map(item)}
      </MenuGroup>
      <MenuSeparator />
      <MenuItem icon="plus" onSelect={() => homesUi.set({ dialog: 'connect' })}>
        Connect a home…
      </MenuItem>
      {saved.length > 0 && (
        <MenuItem icon="gear" onSelect={() => homesUi.set({ dialog: 'manage' })}>
          Manage homes…
        </MenuItem>
      )}
      {workers !== undefined && (
        <>
          <MenuSeparator />
          <MenuItem icon="plus" onSelect={workers.onAdd}>
            Add a worker…
          </MenuItem>
          {workers.any && (
            <MenuItem icon="worker" onSelect={workers.onManage}>
              Manage workers…
            </MenuItem>
          )}
        </>
      )}
      {phones && (
        <>
          <MenuSeparator />
          <MenuItem icon="phone" onSelect={() => homesUi.set({ dialog: 'phones' })}>
            Pair a phone…
          </MenuItem>
        </>
      )}
    </Menu>
  )
}

/**
 * The window's home in its bar, where it goes (`place`): before the tabs where the window has another home to go to,
 * the plug at the end where it has none. Drawn at both, it shows at the one that's right.
 */
export function HomeButton({ place = 'end' }: { place?: HomePlace }) {
  const { host } = useServices()
  const { canPair } = useWindowHome()
  const navigate = useNavigate()
  const { menu } = useHomesUi()
  // Read while the menu is open, so Manage workers… is there where the home has some.
  const listed = useWorkers(menu)
  const computers = () => void navigate({ to: '/settings/$section', params: { section: 'computers' } })
  const workers: MenuWorkers = {
    onAdd: () => {
      homesUi.set({ addWorker: true })
      computers()
    },
    onManage: computers,
    any: (listed?.workers.length ?? 0) > 0,
  }
  return host.homes === undefined ? null : (
    <>
      <Chip homes={host.homes} place={place} workers={workers} phones={canPair} />
      {canPair && place === 'end' && <PhonesFromMenu homes={host.homes} />}
    </>
  )
}

/** Pair a phone…, opened from the menu: here, with the window's services, which the dialog reaches the home through. */
function PhonesFromMenu({ homes }: { homes: HomesHost }) {
  const here = useHomeState(homes)
  const { dialog } = useHomesUi()
  if (dialog !== 'phones' || here === null) return null
  return (
    <PhonesDialog
      home={here.current.kind === 'local' ? 'This Mac' : here.current.home.name}
      onClose={() => homesUi.set({ dialog: null })}
    />
  )
}

export function Chip({
  homes,
  place = 'end',
  workers,
  phones,
}: {
  homes: HomesHost
  place?: HomePlace
  workers?: MenuWorkers | undefined
  phones?: boolean | undefined
}) {
  const { here, overview, others, going, go } = useOtherHomes(homes)
  const setup = useHomeSetup(homes)
  const { dialog } = useHomesUi()
  const described = useId()
  const leads = here !== null && goesElsewhere(here, overview)
  const drawn = here !== null && (place === 'start') === leads
  useEffect(() => {
    if (!drawn) return
    homesUi.set({ chips: homesUi.get().chips + 1 })
    return () => homesUi.set({ chips: homesUi.get().chips - 1, menu: false })
  }, [drawn])
  if (here === null || !drawn) return null
  const menu = (trigger: React.ReactElement) => (
    <HomesMenu homes={homes} here={here} overview={overview} others={others} go={go} workers={workers} phones={phones} trigger={trigger} />
  )
  // A home being set up with its dialog closed: where it's got to, beside the chip, and a press brings it back.
  const setting =
    setup !== null && dialog !== 'connect' ? (
      <SetupChip setup={setup} onShow={() => homesUi.set({ dialog: 'connect', menu: false })} />
    ) : null
  if (!leads)
    return (
      <span className={s.chipRow}>
        {setting}
        {menu(<ChromeButton icon="plug" label={MENU} kbd={SHORTCUT} compact />)}
      </span>
    )
  const remote = here.current.kind === 'local' ? null : here.current.home
  const name = remote === null ? device.This : remote.name
  const down = here.connection === 'disconnected'
  const connecting = here.connection === 'connecting'
  const elsewhere = others.some((home) => home.yours > 0)
  const state =
    remote === null
      ? ''
      : down
        ? ', disconnected'
        : connecting
          ? ', reconnecting'
          : remote.https === undefined
            ? ', over SSH'
            : ', connected'
  return (
    <span className={s.chipRow}>
      {menu(
        <button
          type="button"
          className={`${s.chip} ${s.leading}`}
          data-down={down || undefined}
          title={remote === null ? undefined : (remote.ssh?.target ?? remote.https?.origin ?? '')}
          aria-label={`${going ?? name}${going === null ? state : ''}. ${MENU}`}
          {...(elsewhere ? { 'aria-describedby': described } : {})}
        >
          {going !== null || connecting ? (
            <Spinner size="small" />
          ) : (
            <Icon name={down ? 'unlinked' : remote === null ? 'computer' : 'home'} size={15} />
          )}
          <span className={s.chipName}>{going ?? name}</span>
          {going === null && down && <span className={s.chipDown}>Disconnected</span>}
          {going === null && connecting && <span className={s.chipQuiet}>Reconnecting…</span>}
          <Icon name="chevronD" size={12} className={s.chev} />
          {elsewhere && (
            <span className={s.elsewhere} id={described}>
              <VisuallyHidden>{text.elsewhere}</VisuallyHidden>
            </span>
          )}
        </button>,
      )}
      {remote !== null && down && going === null && (
        <Button size="small" onClick={() => void homes.reconnect().catch(() => undefined)}>
          Reconnect
        </Button>
      )}
      {setting}
    </span>
  )
}

/**
 * What opens over the window for its homes: Connect a home, or Manage homes.
 * File › Computers… (⌘⇧H, Ctrl+Shift+H) opens the chip's menu where there is a
 * chip; Connect a home where there isn't one yet.
 */
export function HomeConnections({ host }: { host: Host; ready?: boolean }) {
  const { dialog } = useHomesUi()
  const here = useHomeState(host.homes)
  const overview = useHomesOverview(host.homes)
  // Whether Connect a home says the relay: the person's Althar account on (its feature flag), followed as it changes.
  const accounts = useFeaturesOf(host).accounts
  useEffect(() => {
    const show = () => {
      const { chips } = homesUi.get()
      if (chips > 0) homesUi.set({ menu: true, dialog: null })
      else homesUi.set({ menu: false, dialog: (overview?.homes.length ?? 0) > 0 ? 'manage' : 'connect' })
    }
    const off = host.homes?.onOpen(show)
    window.addEventListener('althar:show-homes', show)
    return () => {
      off?.()
      window.removeEventListener('althar:show-homes', show)
    }
  }, [host.homes, overview])
  if (host.homes === undefined) return null
  const close = () => homesUi.set({ dialog: null })
  if (dialog === 'connect')
    return (
      <ConnectHome
        homes={host.homes}
        first={overview !== null && overview.homes.length === 0}
        onClose={close}
        said={host}
        accounts={accounts}
      />
    )
  if (dialog === 'manage')
    return (
      <ManageHomes
        homes={host.homes}
        overview={overview}
        here={here}
        onClose={close}
        onConnect={() => homesUi.set({ dialog: 'connect' })}
        said={host}
      />
    )
  return null
}
