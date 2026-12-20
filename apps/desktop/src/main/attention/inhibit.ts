import { randomBytes } from 'node:crypto'

import { BUS, type Call, type SessionBus } from '../system/sessionBus'

/*
 * Keeps this computer awake in a Flatpak (Linear DEV-112), where Electron's
 * blocker can't: its Chromium asks the session over D-Bus by names the
 * sandbox doesn't let it reach (org.gnome.SessionManager, then
 * org.freedesktop.PowerManagement), and says nothing when it can't. The
 * desktop's Inhibit portal is there for every Flatpak, with no permission of
 * its own, and holds the session from suspending for as long as the request
 * stands: until it is closed, or the connection that made it ends. So each
 * hold is a connection of its own to the session's bus, open while it holds.
 * What the portal refuses, at once or later, the hold says, so Settings can.
 */

const PORTAL = { destination: 'org.freedesktop.portal.Desktop', path: '/org/freedesktop/portal/desktop' }
const REQUEST = 'org.freedesktop.portal.Request'
/** Inhibit's flag for the session's suspending: going to sleep when idle, or asked to. */
const SUSPEND = 4

export interface PortalHold {
  /** A connection of its own to the session's bus, for each hold. */
  readonly connect: () => Promise<SessionBus>
  /** What the desktop says the hold is for, where it lists what keeps it awake: read as each hold starts. */
  readonly reason: () => string
}

/**
 * A `Power`'s hold through the Inhibit portal (awake.ts): it holds once the portal answers with its request, and is
 * refused where there's no bus or portal, the portal fails it then or later, or the connection ends while it holds.
 */
export const holdThroughPortal =
  ({ connect, reason }: PortalHold) =>
  (said: (holds: boolean, why?: string) => void): (() => void) => {
    let over = false
    let bus: SessionBus | undefined
    let request: string | undefined
    const refused = (why: unknown) => {
      if (over) return
      over = true
      bus?.close()
      said(false, why instanceof Error ? why.message : String(why))
    }
    const hold = async () => {
      const connected = await connect()
      bus = connected
      if (over) return connected.close()
      void connected.closed.then(() => refused('The session bus closed the connection'))
      // Where the portal will put the request, so its answer can be listened for before it is asked (the portal's own advice).
      const token = `althar_${randomBytes(8).toString('hex')}`
      const handle = `/org/freedesktop/portal/desktop/request/${connected.name.slice(1).replaceAll('.', '_')}/${token}`
      // The portal answers only where its desktop fails the hold; where it holds, it says nothing.
      connected.signals((signal) => {
        if (signal.interface !== REQUEST || signal.member !== 'Response' || (signal.path !== handle && signal.path !== request)) return
        if (signal.first !== 0) refused(`The desktop refused to hold it awake (${String(signal.first)})`)
      })
      const match = `type='signal',sender='${PORTAL.destination}',interface='${REQUEST}',member='Response',path='${handle}'`
      await connected.call({ ...BUS, member: 'AddMatch', body: [['s', match]] })
      const inhibit: Call = {
        ...PORTAL,
        interface: 'org.freedesktop.portal.Inhibit',
        member: 'Inhibit',
        // No window of its own: the hold is the app's, not a window's.
        body: [
          ['s', ''],
          ['u', SUSPEND],
          ['a{sv}', { handle_token: token, reason: reason() }],
        ],
      }
      const answered = await connected.call(inhibit)
      request = typeof answered === 'string' ? answered : handle
      if (!over) said(true)
    }
    hold().catch(refused)
    return () => {
      if (over) return
      over = true
      // Closing the request lets go; so does the connection ending, right after.
      if (request !== undefined) bus?.post({ ...PORTAL, path: request, interface: REQUEST, member: 'Close' })
      bus?.close()
    }
  }
